import type { MouseEvent, PointerEvent } from "react";

import type { CanvasStep, DesignBounds } from "../../generated/bindings";
import {
  type Box,
  type Point,
  type Room,
  type StageTransform,
  type StepCurve,
  facingSide,
  onScreen,
  sidePoint,
  startElementBox,
  stepCurve,
} from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";

/** A label narrower than this on screen is left out, in CSS pixels: its screen is too small to name. */
const minimumLabelWidth = 64;
/** "Start element not found" is marked only on a screen drawn at least this wide, in CSS pixels. */
const minimumMarkedScreen = 120;
/** A step label is drawn only on a step at least this long on screen, in CSS pixels. */
const minimumLabelledStep = 64;
/** How far a step to a missing screen reaches out of its screen, in CSS pixels. */
const missingStub = 56;

/** The start element reports of the steps by step id: its box, or `null` when its selector matched nothing. */
export type StepStarts = ReadonlyMap<string, DesignBounds | null>;

function visible(box: Box, room: Room): boolean {
  return box.x < room.width && box.y < room.height && box.x + box.width > 0 && box.y + box.height > 0;
}

/**
 * How the overlay's labels and steps take the pointer for arranging (REQ-234): on the host's own
 * canvas they select and drag; on a guest's device (D60) they only say why they do not, and a
 * drag on them moves the canvas.
 */
export type OverlayArranging =
  | {
      kind: "arrange";
      selectedStep: string | null;
      onNodePointerDown: (event: PointerEvent, id: string) => void;
      /** A click on a node's label (also the end of a drag; the caller tells them apart). */
      onNodeClick: (event: MouseEvent, id: string) => void;
      /** A double click on a node's label: name a section, or open a screen. */
      onNodeOpen: (id: string) => void;
      onStepPointerDown: (event: PointerEvent, step: string) => void;
      /** A double click on a step: edit its label. */
      onStepOpen: (step: string) => void;
    }
  | { kind: "unavailable"; reason: string };

/** A step as drawn: its curve, an outline of its start element, and its marks. */
interface DrawnStep {
  step: CanvasStep;
  curve: StepCurve;
  outline: Box | null;
  /** The start element's selector matched nothing (REQ-232.1). */
  notFound: Point | null;
  missing: boolean;
}

function drawStep(
  step: CanvasStep,
  model: CanvasModel,
  transform: StageTransform,
  starts: StepStarts,
): DrawnStep | null {
  const from = model.boxes.get(step.from_node);
  const to = model.boxes.get(step.to_node);
  if (from === undefined && to === undefined) return null;
  if (from === undefined || to === undefined) {
    // One end is a node the canvas does not have: a short arrow out of the other end, marked "Missing screen".
    const known = onScreen((from ?? to) as Box, transform);
    const side = (from === undefined ? step.to_side : step.from_side) ?? "right";
    const start = sidePoint(known, side);
    const reach = {
      top: { x: 0, y: -1 },
      right: { x: 1, y: 0 },
      bottom: { x: 0, y: 1 },
      left: { x: -1, y: 0 },
    }[side];
    const end = { x: start.x + reach.x * missingStub, y: start.y + reach.y * missingStub };
    const opposite = { top: "bottom", right: "left", bottom: "top", left: "right" } as const;
    return {
      step,
      curve: stepCurve(start, side, end, opposite[side]),
      outline: null,
      notFound: null,
      missing: true,
    };
  }
  const fromShown = onScreen(from, transform);
  const toShown = onScreen(to, transform);
  const endSide = step.to_side ?? facingSide(to, from);
  const end = sidePoint(toShown, endSide);
  const report = step.start_element === null ? undefined : starts.get(step.id);
  const elementBox = report === undefined || report === null ? null : startElementBox(from, report);
  if (elementBox !== null) {
    const outline = onScreen(elementBox, transform);
    const startSide = facingSide(elementBox, to);
    return {
      step,
      curve: stepCurve(sidePoint(outline, startSide), startSide, end, endSide),
      outline,
      notFound: null,
      missing: false,
    };
  }
  const startSide = step.from_side ?? facingSide(from, to);
  const start = sidePoint(fromShown, startSide);
  return {
    step,
    curve: stepCurve(start, startSide, end, endSide),
    outline: null,
    notFound: report === null && fromShown.width >= minimumMarkedScreen ? start : null,
    missing: false,
  };
}

/**
 * What the canvas draws over its stage at constant size on screen (SPEC-024 REQ-232.1, .2, design
 * §20): section titles, each screen's label (name, state, size; Start on the start screen), the
 * captions of screens that cannot be shown and of placeholders, and the steps as arrows from their
 * start element's box (or their screen's side, marked "start element not found" when the selector
 * matched nothing) to their target's side, with their labels, and "Start element may move" on a
 * step whose start element is found by its place in the page (design §22). It maps canvas
 * coordinates through the stage transform. With `arranging`, the labels of the canvas's own nodes
 * and the steps take the pointer (REQ-234); the rest takes none.
 */
export function CanvasOverlay({
  model,
  transform,
  room,
  starts,
  arranging = null,
}: {
  model: CanvasModel;
  transform: StageTransform;
  room: Room;
  starts: StepStarts;
  arranging?: OverlayArranging | null;
}) {
  const steps = model.steps
    .map((step) => drawStep(step, model, transform, starts))
    .filter((drawn): drawn is DrawnStep => drawn !== null);
  const arrange = arranging?.kind === "arrange" ? arranging : null;
  const unavailable = arranging?.kind === "unavailable" ? arranging.reason : undefined;
  /** The pointer handlers of the label of node `id`, when it is one of the canvas file's. */
  const nodeHandlers = (id: string) =>
    !model.ownNodes.has(id)
      ? {}
      : arrange === null
        ? { title: unavailable, "data-arrange": unavailable === undefined ? undefined : "unavailable" }
        : {
            "data-arrange": "arrange",
            onPointerDown: (event: PointerEvent) => {
              arrange.onNodePointerDown(event, id);
            },
            onClick: (event: MouseEvent) => {
              arrange.onNodeClick(event, id);
            },
            onDoubleClick: () => {
              arrange.onNodeOpen(id);
            },
          };
  const stepHandlers = (id: string) =>
    arrange === null
      ? {}
      : {
          onPointerDown: (event: PointerEvent) => {
            arrange.onStepPointerDown(event, id);
          },
          onDoubleClick: () => {
            arrange.onStepOpen(id);
          },
        };
  return (
    <div className="canvas-overlay" aria-hidden="true" data-arranging={arrange === null ? undefined : true}>
      <svg className="canvas-steps" width={room.width} height={room.height}>
        {steps.map(({ step, curve, outline, missing }) => (
          <g
            key={step.id}
            className="canvas-step"
            data-step-id={step.id}
            data-missing={missing || undefined}
            data-selected={arrange?.selectedStep === step.id || undefined}
          >
            {outline !== null && (
              <rect
                className="canvas-step-outline"
                x={outline.x}
                y={outline.y}
                width={outline.width}
                height={outline.height}
                rx={3}
              />
            )}
            <path className="canvas-step-path" d={curve.path} />
            <path className="canvas-step-arrow" d={curve.arrow} />
            {arrange !== null && (
              <path className="canvas-step-hit" d={curve.path} {...stepHandlers(step.id)} />
            )}
          </g>
        ))}
      </svg>
      {steps.map(({ step, curve, notFound, missing }) => {
        const label = missing ? "Missing screen" : step.label;
        const labelled =
          label !== null && label.length > 0 && (missing || curve.length >= minimumLabelledStep);
        const mayMove = step.fragile && !missing && notFound === null && curve.length >= minimumLabelledStep;
        return (
          <span key={step.id}>
            {labelled && (
              <span
                className="canvas-step-label"
                data-step-id={step.id}
                data-missing={missing || undefined}
                data-selected={arrange?.selectedStep === step.id || undefined}
                style={{
                  transform: `translate(${String(curve.middle.x)}px, ${String(curve.middle.y)}px) translate(-50%, -50%)`,
                }}
                {...stepHandlers(step.id)}
              >
                {label}
              </span>
            )}
            {mayMove && (
              <span
                className="canvas-step-fragile"
                data-step-id={step.id}
                style={{
                  transform: `translate(${String(curve.middle.x)}px, ${String(curve.middle.y)}px) translate(-50%, ${labelled ? "12px" : "-50%"})`,
                }}
              >
                Start element may move
              </span>
            )}
            {notFound !== null && (
              <span
                className="canvas-step-not-found"
                data-step-id={step.id}
                style={{
                  transform: `translate(${String(notFound.x)}px, ${String(notFound.y)}px) translate(-50%, 6px)`,
                }}
              >
                Start element not found
              </span>
            )}
          </span>
        );
      })}
      {model.sections.map((section) => {
        const shown = onScreen(section.box, transform);
        if (
          section.label === null ||
          section.label.length === 0 ||
          !visible({ ...shown, y: shown.y - 24 }, room)
        )
          return null;
        return (
          <span
            key={section.id}
            className="canvas-section-title"
            data-node-id={section.id}
            data-color={section.color ?? undefined}
            style={{
              transform: `translate(${String(shown.x)}px, ${String(shown.y)}px) translateY(-100%)`,
              maxWidth: Math.max(shown.width, 120),
            }}
            {...nodeHandlers(section.id)}
          >
            {section.label}
          </span>
        );
      })}
      {[...model.labels].map(([id, label]) => {
        const box = model.boxes.get(id);
        if (box === undefined) return null;
        const shown = onScreen(box, transform);
        if (shown.width < minimumLabelWidth || !visible({ ...shown, y: shown.y - 20 }, room)) return null;
        return (
          <span
            key={id}
            className="canvas-screen-label"
            data-node-id={id}
            style={{
              transform: `translate(${String(shown.x)}px, ${String(shown.y)}px) translateY(-100%)`,
              maxWidth: shown.width,
            }}
            {...nodeHandlers(id)}
          >
            {label.start && <span className="canvas-start-badge">Start</span>}
            <span className="canvas-screen-name">{label.name}</span>
            {label.state !== null && <span className="canvas-screen-detail">{label.state}</span>}
            <span className="canvas-screen-detail">{label.detail}</span>
          </span>
        );
      })}
      {model.standIns.map((standIn) => {
        const shown = onScreen(standIn.box, transform);
        if (shown.width < 72 || shown.height < 32 || !visible(shown, room)) return null;
        return (
          <span
            key={standIn.id}
            className="canvas-stand-in-caption"
            style={{ left: shown.x, top: shown.y, width: shown.width, height: shown.height }}
          >
            <span className="canvas-stand-in-title">{standIn.title}</span>
            {standIn.file !== null && <span className="canvas-stand-in-file">{standIn.file}</span>}
          </span>
        );
      })}
    </div>
  );
}
