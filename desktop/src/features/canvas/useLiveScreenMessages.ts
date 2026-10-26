import { type RefObject, useEffect, useMemo, useState } from "react";

import type { CanvasStep, DesignBounds, DesignMessage } from "../../generated/bindings";
import { postToDesignFrame } from "../../ipc/design";
import type { CanvasModel } from "./canvasModel";
import { stepSelectors } from "./canvasModel";
import type { StepStarts } from "./CanvasOverlay";
import type { CanvasArrange } from "./useCanvasArrange";
import type { CanvasSelection } from "./useCanvasSelection";
import { type LiveFrames, useScreenMessages } from "./useScreenMessages";

/** A screen without scripts sends no `Ready`: it counts as rendered this long after its `load`, in milliseconds. */
const renderedAfterLoad = 300;

const noSteps: CanvasStep[] = [];

/**
 * The canvas's conversation with its live screens (SPEC-024 design §20, §22): tells each screen
 * the tool it holds (Select for the screens `holdingSelect` names, else none) and the selectors of
 * the steps leaving it, again when either changes and when the screen reports `Ready`; keeps where
 * each screen's step start elements are, by the revision it reported them for (a screen that
 * stops running live keeps its last report); and routes hover, picks, clears and boxes to the
 * request selection (`selecting`) or to arranging (`pickingScreen`). A forwarded key reaches
 * `onKey` only while the person acts in that screen (D50). Returns the merged step starts, the
 * messages' failure and the frames' `load` handler, which marks a screen without scripts rendered.
 */
export function useLiveScreenMessages({
  frames,
  model,
  holdingSelect,
  selecting,
  pickingScreen,
  canvasSelection,
  arrange,
  markRendered,
  onKey,
}: {
  frames: RefObject<LiveFrames>;
  model: CanvasModel | null;
  /** The screens holding Select: those places are picked on, and the screen picking a step's start. */
  holdingSelect: ReadonlySet<string>;
  /** The screens holding the canvas's own Select for a request's places. */
  selecting: ReadonlySet<string>;
  /** The selected screen while it holds Select for a step's start element. */
  pickingScreen: string | null;
  canvasSelection: CanvasSelection;
  arrange: CanvasArrange;
  markRendered: (id: string, viewId: string) => void;
  onKey: (key: Extract<DesignMessage, { Key: unknown }>["Key"]) => void;
}) {
  const holdingKey = [...holdingSelect].sort().join("\u0000");
  useEffect(() => {
    for (const [id, { frame }] of frames.current) {
      const target = frame.contentWindow;
      if (target !== null)
        postToDesignFrame(target, {
          name: "setTool",
          payload: { tool: holdingSelect.has(id) ? "select" : "none" },
        });
    }
    // `holdingKey` names `holdingSelect` by value; a screen that starts running live is told when it is ready.
  }, [holdingKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const [reports, setReports] = useState<
    ReadonlyMap<string, { revision: string; steps: ReadonlyMap<string, DesignBounds | null> }>
  >(new Map());
  const steps = model?.steps ?? noSteps;
  // Steps added, removed or changed by arranging reach the screens that already run live (a screen
  // that starts running gets them when it is ready).
  useEffect(() => {
    for (const [id, { frame }] of frames.current) {
      const target = frame.contentWindow;
      if (target !== null)
        postToDesignFrame(target, { name: "setSteps", payload: { steps: stepSelectors(steps, id) } });
    }
  }, [frames, steps]);

  const requestSelection = canvasSelection.selection;
  const messages = useScreenMessages(
    frames,
    {
      ready: (id, readyView, fontsReady) => {
        const frame = frames.current.get(id)?.frame.contentWindow;
        if (frame !== null && frame !== undefined) {
          postToDesignFrame(frame, { name: "setSteps", payload: { steps: stepSelectors(steps, id) } });
          if (holdingSelect.has(id))
            postToDesignFrame(frame, { name: "setTool", payload: { tool: "select" } });
        }
        canvasSelection.syncScreen(id);
        if (fontsReady) markRendered(id, readyView.view_id);
      },
      stepBoxes: (id, boxesView, message) => {
        setReports((current) =>
          new Map(current).set(id, {
            revision: boxesView.revision,
            steps: new Map(message.steps.map(({ step, bounds }) => [step, bounds])),
          }),
        );
      },
      hover: (id, _view, bounds) => {
        if (selecting.has(id)) canvasSelection.hovered(id, bounds);
        else if (id === pickingScreen) arrange.hovered(id, bounds);
      },
      pick: (id, pickView, pick) => {
        if (selecting.has(id)) canvasSelection.picked(id, pickView, pick);
        else if (id === pickingScreen) arrange.picked(id, pickView.revision, pick);
      },
      clear: (id, shift) => {
        if (selecting.has(id)) requestSelection.clear(shift);
        else arrange.pickCleared(id);
      },
      boxes: (id, _view, places) => {
        canvasSelection.boxes(id, places);
      },
      key: (_id, key, acting) => {
        // Keys forwarded by a screen holding Select, only while the person acts in it (D50).
        if (acting) onKey(key);
      },
    },
    holdingSelect.size > 0,
  );

  const onLoaded = (id: string) => {
    const loaded = frames.current.get(id)?.view;
    if (loaded === undefined || loaded.scripts) return;
    window.setTimeout(() => {
      if (frames.current.get(id)?.view.view_id === loaded.view_id) markRendered(id, loaded.view_id);
    }, renderedAfterLoad);
  };

  const starts = useMemo<StepStarts>(() => {
    const merged = new Map<string, DesignBounds | null>();
    for (const screen of model?.screens ?? []) {
      const report = reports.get(screen.id);
      if (report?.revision !== screen.revision) continue;
      for (const [step, bounds] of report.steps) merged.set(step, bounds);
    }
    return merged;
  }, [model, reports]);

  return { starts, messages, onLoaded };
}
